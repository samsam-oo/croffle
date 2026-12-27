import {
  Ban,
  CircleAlert,
  CircleCheck,
  CircleDashed,
  LoaderCircle,
  ShieldAlert,
} from "lucide-react";
import { Fragment, memo, useRef, useState, type ReactNode } from "react";

import { cn } from "../../ui";
import type { Shot } from "../screen/shots";
import { Arrival } from "./Arrival";
import { Disclosure, StatusLine } from "./Disclosure";
import { ErrorLine, Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import type { Tool } from "./rows";
import { ShotStrip } from "./ShotStrip";
import {
  browserErrorMessage,
  errorMessage,
  onDefaultBrowser,
  parseChannelCommand,
  reveal,
} from "./text";
import {
  agentErrorMessage,
  failed,
  mcpFailed,
  scopeName,
  shellEnd,
  shellErrorMessage,
  targetOf,
  toolKind,
  type ToolKind,
} from "./tool";
import { ToolCount } from "./ToolCount";
import { useLineGlide } from "./useLineGlide";

/**
 * Where a tool call stands, as far as the loaded log tells: `stopped` and
 * `interrupted` when its turn was stopped or failed before any outcome,
 * `unknown` when the turn went on without one, `ended` when a shell command
 * ended without telling whether it succeeded or results of steps that ran at
 * the same time cannot be told apart, `clipped` when its end was not loaded.
 */
type State =
  | "running"
  | "done"
  | "failed"
  | "stopped"
  | "interrupted"
  | "unknown"
  | "ended"
  | "clipped";

/** Starts a computer action's `result` that holds the node's own error. */
const NODE_ERROR = "error: ";

/**
 * Why a tool call failed: null when it did not, "" when the log tells no
 * more than that. The engine logs its own faults as `error`, but a computer
 * or browser action the node could not do, or an MCP tool that failed, as a
 * `result`. A file's `result` is free text and never read as a failure; of a
 * shell command nothing but how it ended is told.
 */
function failureOf({ action, outcome }: Tool, kind: ToolKind): string | null {
  if (outcome === null) {
    return null;
  }
  const { text } = outcome;
  // The provider never sends its page or search results to the chat log.
  if (action.startsWith("/web ")) {
    if (outcome.kind === "error") {
      return text === "unavailable" ? agentErrorMessage(text) : "";
    }
    return text === "ok" ? null : "";
  }
  if (kind.shell !== null) {
    if (outcome.kind === "error") {
      return shellErrorMessage(text);
    }
    return shellEnd(kind.shell, text) === "failed" ? "" : null;
  }
  if (outcome.kind === "error") {
    if (kind.agent) {
      return agentErrorMessage(text);
    }
    return onDefaultBrowser(kind.action)
      ? browserErrorMessage(text)
      : errorMessage(text, outcome.channel);
  }
  if (mcpFailed(action, text)) {
    return "";
  }
  const verb = kind.action?.verb;
  if (verb === "browser") {
    return text === "Browser action failed" ? "" : null;
  }
  if (verb !== "computer") {
    return null;
  }
  if (
    text === "Screen observation failed" ||
    text === `${NODE_ERROR}action failed`
  ) {
    return "";
  }
  return text.startsWith(NODE_ERROR) ? text.slice(NODE_ERROR.length) : null;
}

/** Results that say no more than that the action is done. */
const ACKNOWLEDGED: Readonly<Record<string, true>> = {
  ok: true,
  sent: true,
  reacted: true,
};

/** Whether the result of a call that did not fail tells more than its line. */
function informs(text: string, kind: ToolKind): boolean {
  if (kind.shell !== null) {
    return false;
  }
  switch (kind.action?.verb) {
    case undefined:
      return kind.untrusted || !Object.hasOwn(ACKNOWLEDGED, text);
    // Only confirmed in the log; what the AI saw went to the AI alone.
    case "computer":
    case "browser":
    case "run":
      return false;
    case "read":
    case "write":
      return true;
  }
}

/**
 * What the AI gave the action, in full: the file's path and new contents, or
 * the message for a room. Null for any other call, whose request is internal
 * or, like a shell command, may be private, and is never shown.
 */
function givenOf(tool: Tool, { action }: ToolKind): string | null {
  if (action === null) {
    const command = parseChannelCommand(tool.action);
    return command?.verb === "say" ? command.text : null;
  }
  if (action.verb === "computer" || action.verb === "browser") {
    return null;
  }
  return action.contents === null
    ? action.target
    : `${action.target}\n${action.contents}`;
}

/** What the line says of the call, without what is missing about it. */
function labelOf({ outcome }: Tool, { phrase }: ToolKind, state: State) {
  switch (state) {
    case "running":
      return `${phrase.doing}…`;
    case "done":
    case "ended":
      return phrase.done;
    case "failed":
      // A `result` tells of one that ran, an `error` of one refused.
      return outcome?.kind === "result" && phrase.failed !== undefined
        ? phrase.failed
        : failed(phrase);
    case "stopped":
    case "interrupted":
    case "unknown":
    case "clipped":
      return phrase.base;
  }
}

function stateOf(tool: Tool, kind: ToolKind, clipped: boolean): State {
  const { outcome } = tool;
  if (outcome !== null) {
    if (kind.shell !== null && outcome.kind === "result") {
      return shellEnd(kind.shell, outcome.text);
    }
    return failureOf(tool, kind) === null ? "done" : "failed";
  }
  if (clipped) {
    return "clipped";
  }
  if (tool.interrupted !== null) {
    return tool.interrupted === "stopped" ? "stopped" : "interrupted";
  }
  if (tool.settled) {
    if (tool.unclear) {
      return "ended";
    }
    // Only a failure of these is logged: the turn going on means it answered.
    return kind.silent ? "done" : "unknown";
  }
  return "running";
}

/** Said after the name when no outcome is known. */
const SUFFIX: Readonly<Partial<Record<State, string>>> = {
  stopped: "· stopped",
  interrupted: "· reply failed",
  unknown: "· no result",
  ended: "· outcome unknown",
};

/** Said when opened, in place of an outcome the log does not have. */
const MISSING: Readonly<Partial<Record<State, string>>> = {
  stopped: "The reply was stopped before a result was recorded.",
  interrupted: "The reply failed before a result was recorded.",
  unknown: "No result was recorded.",
  ended: "The command finished, but whether it succeeded was not recorded.",
  clipped: "Its result is past the loaded messages.",
};

/** How a call stands, among the facts of an opened one. */
const STATUS: Readonly<Record<State, string>> = {
  running: "Running",
  done: "Done",
  failed: "Failed",
  stopped: "Stopped",
  interrupted: "Reply failed",
  unknown: "No result",
  ended: "Outcome unknown",
  clipped: "Result not loaded",
};

/** "850 ms", "2.3 s", or "2 min 5 s". */
function duration(ms: number): string {
  if (ms < 1000) {
    return ms < 1 ? "<1 ms" : `${String(Math.round(ms))} ms`;
  }
  const tenths = Math.round(ms / 100);
  if (tenths < 600) {
    return `${(tenths / 10).toFixed(1)} s`;
  }
  const seconds = Math.round(ms / 1000);
  return `${String(Math.floor(seconds / 60))} min ${String(seconds % 60)} s`;
}

function Fact({
  label,
  children,
}: {
  readonly label: string;
  readonly children: ReactNode;
}) {
  return (
    <div className="flex min-w-0 items-baseline gap-3">
      <dt className="w-16 shrink-0">{label}</dt>
      <dd className="min-w-0 wrap-anywhere text-foreground">{children}</dd>
    </div>
  );
}

/** What the log safely tells of a call, one fact a line. */
function Facts({
  tool: { detail = {}, elapsedMs },
  action,
  state,
}: {
  readonly tool: Tool;
  /** What it does, as a plain request. */
  readonly action: string;
  readonly state: State;
}) {
  const { service, tool, scope, host, query, sources, page, continued } =
    detail;
  const memory = scope === undefined ? undefined : scopeName(scope);
  return (
    <dl className="flex min-w-0 flex-col gap-1">
      <Fact label="Action">{action}</Fact>
      {service === undefined ? null : (
        <Fact label="Service">
          <PlainText text={service} strict />
        </Fact>
      )}
      {tool === undefined ? null : (
        <Fact label="Tool">
          <span className="font-mono">
            <PlainText text={tool} strict />
          </span>
        </Fact>
      )}
      {memory === undefined ? null : <Fact label="Memory">{memory}</Fact>}
      {host === undefined ? null : (
        <Fact label="Site">
          <PlainText text={host} strict />
        </Fact>
      )}
      {query === undefined ? null : (
        <Fact label="Query">
          <PlainText text={query} strict />
        </Fact>
      )}
      {sources === undefined ? null : (
        <Fact label="Sources">{sources.join(", ")}</Fact>
      )}
      {page === undefined ? null : <Fact label="Page">{page}</Fact>}
      {continued === true ? (
        <Fact label="Page">Continued from an earlier one</Fact>
      ) : null}
      <Fact label="Status">{STATUS[state]}</Fact>
      {elapsedMs === undefined ? null : (
        <Fact label="Time">
          <span className="tabular-nums">{duration(elapsedMs)}</span>
        </Fact>
      )}
    </dl>
  );
}

function StateIcon({ state }: { readonly state: State }) {
  switch (state) {
    case "running":
      return (
        <LoaderCircle
          aria-hidden="true"
          className="size-4 shrink-0 sign-in-spinner"
        />
      );
    case "done":
      return <CircleCheck aria-hidden="true" className="size-4 shrink-0" />;
    case "failed":
      return (
        <CircleAlert
          aria-hidden="true"
          className="size-4 shrink-0 text-destructive"
        />
      );
    case "stopped":
      return <Ban aria-hidden="true" className="size-4 shrink-0" />;
    case "interrupted":
    case "unknown":
    case "ended":
    case "clipped":
      return <CircleDashed aria-hidden="true" className="size-4 shrink-0" />;
  }
}

interface CallProps {
  readonly tool: Tool;
  /** Its outcome may lie past the loaded messages, so no progress shows. */
  readonly clipped: boolean;
  /** The screenshot the AI got from it, if this page has it. */
  readonly shot?: Shot | undefined;
}

/**
 * An action the AI ran during its turn without needing approval: one quiet
 * line that says what it is doing or did, and to what: a file, or the
 * service, tool, page, memory, or site the engine logs with it. It opens only
 * when there is more to read: those facts and how long it took, the file or
 * message it was given, with hidden characters revealed, its output, why it
 * failed, or why no result is known. How the AI asked for it is never shown,
 * nor is a shell command or its output, also from logs that still hold them.
 * A screenshot the AI got from it is among what there is to read, and loads
 * only while the call and the list it is in are both open.
 * Messages read from a room are marked as untrusted. Tools whose answers the
 * engine never logs read as done once the turn goes on or finishes; a turn
 * stopped or failed before any outcome says so instead.
 */
export function ToolCall({ tool, clipped, shot }: CallProps) {
  const kind = toolKind(tool.action);
  const { action } = kind;
  const { outcome } = tool;
  const state = stateOf(tool, kind, clipped);
  const label = labelOf(tool, kind, state);
  const icon = <StateIcon state={state} />;
  const given = givenOf(tool, kind);
  const failure = failureOf(tool, kind);
  const output =
    outcome !== null && failure === null && informs(outcome.text, kind)
      ? outcome
      : null;
  const missing =
    state === "ended" && tool.unclear
      ? "Steps may have run at the same time, so its result cannot be told apart."
      : MISSING[state];
  const { detail, elapsedMs } = tool;
  const known = detail !== undefined || elapsedMs !== undefined;
  if (
    !known &&
    given === null &&
    !failure &&
    output === null &&
    missing === undefined &&
    shot === undefined
  ) {
    return <StatusLine icon={icon}>{label}</StatusLine>;
  }
  // The path, or what else it was about, on one line; all of it is inside.
  const path = action === null || given === null ? null : action.target;
  const target = path ?? (detail === undefined ? null : targetOf(detail));
  const suffix = SUFFIX[state];
  // Only the target is ever cut: what happened to it stays whole
  // beside it, and wraps on a narrow screen.
  const whole = cn("min-w-0 wrap-break-word", target !== null && "sm:shrink-0");
  // The whole line, hidden characters spelled out, for a pointer on a cut one.
  const line = [
    label,
    ...(target === null
      ? []
      : [
          reveal(target, true)
            .map((segment) => (segment.hidden ? segment.code : segment.text))
            .join(""),
        ]),
    ...(suffix === undefined ? [] : [suffix]),
  ].join(" ");
  return (
    <Disclosure
      compact
      wrap
      icon={icon}
      title={line}
      summary={
        <>
          <span className={cn("font-medium text-foreground", whole)}>
            {label}
          </span>
          {target === null ? null : (
            <>
              {" "}
              <span
                className={cn("min-w-0 truncate", path !== null && "font-mono")}
              >
                <PlainText text={target} strict />
              </span>
            </>
          )}
          {suffix === undefined ? null : (
            <>
              {" "}
              <span className={cn(whole)}>{suffix}</span>
            </>
          )}
        </>
      }
    >
      {() => (
        <>
          {known ? (
            <Facts tool={tool} action={kind.phrase.base} state={state} />
          ) : null}
          {given === null ? null : (
            <pre
              className="
                font-mono text-sm wrap-break-word whitespace-pre-wrap
                text-foreground
              "
            >
              <PlainText text={given} strict />
            </pre>
          )}
          {failure ? (
            <ErrorLine>
              <PlainText text={failure} />
            </ErrorLine>
          ) : null}
          {output !== null && kind.untrusted ? (
            <p className="flex items-center gap-2">
              <ShieldAlert aria-hidden="true" className="size-4 shrink-0" />
              <span className="font-medium">External, untrusted</span>
            </p>
          ) : null}
          {output === null ? null : (
            // Always verbatim: text read from a room may look like a delivery.
            <Outcome outcome={{ ...output, channel: false }} />
          )}
          {missing === undefined ? null : <p>{missing}</p>}
          {shot === undefined ? null : <ShotStrip shot={shot} />}
        </>
      )}
    </Disclosure>
  );
}

function sameSources(
  a: readonly string[] | undefined,
  b: readonly string[] | undefined,
): boolean {
  if (a === undefined || b === undefined) {
    return a === b;
  }
  return a.length === b.length && a.every((host, i) => host === b[i]);
}

/** The timeline rebuilds calls, including their outcome and facts, on every event. */
function sameCall(a: Tool, b: Tool): boolean {
  return (
    a === b ||
    (a.key === b.key &&
      a.botId === b.botId &&
      a.action === b.action &&
      a.settled === b.settled &&
      a.interrupted === b.interrupted &&
      a.unclear === b.unclear &&
      a.elapsedMs === b.elapsedMs &&
      a.outcome?.kind === b.outcome?.kind &&
      a.outcome?.text === b.outcome?.text &&
      a.outcome?.channel === b.outcome?.channel &&
      a.outcome?.actorId === b.outcome?.actorId &&
      (a.detail === b.detail ||
        (a.detail !== undefined &&
          b.detail !== undefined &&
          a.detail.service === b.detail.service &&
          a.detail.tool === b.detail.tool &&
          a.detail.scope === b.detail.scope &&
          a.detail.host === b.detail.host &&
          a.detail.query === b.detail.query &&
          sameSources(a.detail.sources, b.detail.sources) &&
          a.detail.page === b.detail.page &&
          a.detail.continued === b.detail.continued)))
  );
}

const ToolRow = memo(
  function ToolRow({
    arriving,
    tool,
    clipped,
    shot,
  }: CallProps & { readonly arriving: boolean }) {
    return (
      <li className="max-w-full min-w-0">
        <Arrival
          arriving={arriving}
          effect="fade"
          className="flex min-w-0 flex-col items-start"
        >
          <ToolCall tool={tool} clipped={clipped} shot={shot} />
        </Arrival>
      </li>
    );
  },
  (a, b) =>
    a.arriving === b.arriving &&
    a.clipped === b.clipped &&
    a.shot === b.shot &&
    sameCall(a.tool, b.tool),
);

interface GroupProps {
  readonly tools: readonly Tool[];
  /** Keys of calls whose outcome may lie past the loaded messages. */
  readonly clipped: ReadonlySet<string>;
  /** The screenshots this page has, by the key of their call. */
  readonly shots: ReadonlyMap<string, Shot>;
  /** Whether the call with that key comes in in sight. */
  readonly arrives: (key: string) => boolean;
}

function ToolList({ tools, clipped, shots, arrives }: GroupProps) {
  // Calls that came in while closed are just there when the list opens.
  const [through] = useState(() => tools.at(-1)?.key);
  const last = tools.findIndex((tool) => tool.key === through);
  return (
    <ul className="-mr-3 flex min-w-0 flex-col items-start gap-0.5">
      {tools.map((tool, index) => (
        <ToolRow
          key={tool.key}
          arriving={index > last && arrives(tool.key)}
          tool={tool}
          clipped={clipped.has(tool.key)}
          shot={shots.get(tool.key)}
        />
      ))}
    </ul>
  );
}

/**
 * What a group says of its calls that are not plainly done, in this order:
 * what went wrong comes first.
 */
const NOTES: readonly (readonly [State, (count: number) => string])[] = [
  ["failed", (count) => `${String(count)} failed`],
  ["stopped", (count) => `${String(count)} stopped`],
  ["interrupted", () => "reply failed"],
  ["unknown", (count) => `${String(count)} without a result`],
  ["ended", (count) => `${String(count)} with unknown outcome`],
  [
    "clipped",
    (count) =>
      `${String(count)} ${count === 1 ? "result" : "results"} not loaded`,
  ],
  ["running", () => "Running…"],
];

/**
 * Consecutive tool calls of one bot, also a single one, under one quiet line:
 * how many there are, and any that failed, still run, or have no known
 * outcome. Closed at first, it opens to each call in order as its own line.
 * It stays as the user left it while calls are added, until the chat is left
 * (see `foldToolCalls` in Conversation). As its line changes, the number and
 * the line's end glide along, and a call that comes in sight fades in.
 * The screenshot the AI got from a call is inside that call.
 */
export function ToolCallGroup(props: GroupProps) {
  const { tools, clipped } = props;
  const counts = new Map<State, number>();
  for (const tool of tools) {
    const state = stateOf(tool, toolKind(tool.action), clipped.has(tool.key));
    counts.set(state, (counts.get(state) ?? 0) + 1);
  }
  const state: State = counts.has("running")
    ? "running"
    : (NOTES.find(([noted]) => counts.has(noted))?.[0] ?? "done");
  const notes = NOTES.flatMap(([noted, say]) => {
    const count = counts.get(noted);
    return count === undefined ? [] : [`· ${say(count)}`];
  });
  const noun = tools.length === 1 ? "tool call" : "tool calls";
  const title = [`${String(tools.length)} ${noun}`, ...notes].join(" ");
  const lead = tools[0]?.key;
  const line = useRef<HTMLSpanElement>(null);
  useLineGlide(line, title, lead);
  return (
    <Disclosure
      nested
      wrap
      lineRef={line}
      icon={<StateIcon state={state} />}
      title={title}
      summary={
        <>
          <span className="shrink-0 font-medium text-foreground">
            <ToolCount key={lead} count={tools.length} /> {noun}
          </span>
          {notes.map((note) => (
            <Fragment key={note}>
              {" "}
              <span
                className="
                  min-w-0
                  sm:truncate
                "
              >
                {note}
              </span>
            </Fragment>
          ))}
        </>
      }
    >
      {() => <ToolList {...props} />}
    </Disclosure>
  );
}
