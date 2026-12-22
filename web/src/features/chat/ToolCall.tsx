import {
  Ban,
  CircleAlert,
  CircleCheck,
  CircleDashed,
  LoaderCircle,
  ShieldAlert,
} from "lucide-react";
import { Fragment, useRef, useState } from "react";

import { cn } from "../../ui";
import { Disclosure, StatusLine } from "./Disclosure";
import { ErrorLine, Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import type { Tool } from "./rows";
import { errorMessage, parseChannelCommand, reveal } from "./text";
import {
  agentErrorMessage,
  failed,
  shellEnd,
  shellErrorMessage,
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
 * or browser action the node could not do as a `result`. A file's `result` is
 * free text and never read as a failure; of a shell command nothing but how
 * it ended is told.
 */
function failureOf({ outcome }: Tool, kind: ToolKind): string | null {
  if (outcome === null) {
    return null;
  }
  const { text } = outcome;
  if (kind.shell !== null) {
    if (outcome.kind === "error") {
      return shellErrorMessage(text);
    }
    return shellEnd(kind.shell, text) === "failed" ? "" : null;
  }
  if (outcome.kind === "error") {
    return kind.agent
      ? agentErrorMessage(text)
      : errorMessage(text, outcome.channel);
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

/**
 * An action the AI ran during its turn without needing approval: one quiet
 * line that says what it is doing or did. It opens only when there is more to
 * read: the file or message it was given, with hidden characters revealed,
 * its output, why it failed, or why no result is known. How the AI asked for
 * it is never shown, nor is a shell command or its output, also from logs
 * that still hold them. Messages read from a room are marked as
 * untrusted. Tools whose answers the engine never logs read as done once the
 * turn goes on or finishes; a turn stopped or failed before any outcome says
 * so instead.
 */
export function ToolCall({
  tool,
  clipped = false,
}: {
  readonly tool: Tool;
  /** Its outcome may lie past the loaded messages, so no progress shows. */
  readonly clipped?: boolean;
}) {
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
  if (given === null && !failure && output === null && missing === undefined) {
    return <StatusLine icon={icon}>{label}</StatusLine>;
  }
  // The path, on one line; the exact text is inside.
  const detail = action === null || given === null ? null : action.target;
  const suffix = SUFFIX[state];
  // Only the path is ever cut: what happened to it stays whole
  // beside it, and wraps on a narrow screen.
  const whole = cn("min-w-0 wrap-break-word", detail !== null && "sm:shrink-0");
  // The whole line, hidden characters spelled out, for a pointer on a cut one.
  const line = [
    label,
    ...(detail === null
      ? []
      : [
          reveal(detail, true)
            .map((segment) => (segment.hidden ? segment.code : segment.text))
            .join(""),
        ]),
    ...(suffix === undefined ? [] : [suffix]),
  ].join(" ");
  return (
    <Disclosure
      wrap
      icon={icon}
      title={line}
      summary={
        <>
          <span className={cn("font-medium text-foreground", whole)}>
            {label}
          </span>
          {detail === null ? null : (
            <>
              {" "}
              <span className="min-w-0 truncate font-mono">
                <PlainText text={detail} strict />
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
    </Disclosure>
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
 * Consecutive tool calls of one bot as one quiet line, closed at first: how
 * many there are, and any that failed, still run, or have no known outcome.
 * Opened, it lists each call in order as its own line. It stays as the user
 * left it while calls are added. As its line changes, the number and the
 * line's end glide along.
 */
export function ToolCallGroup({
  tools,
  clipped,
}: {
  readonly tools: readonly Tool[];
  /** Keys of calls whose outcome may lie past the loaded messages. */
  readonly clipped: ReadonlySet<string>;
}) {
  // The calls render from the first opening on, and then keep their own state.
  const [opened, setOpened] = useState(false);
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
  const title = [`${String(tools.length)} tool calls`, ...notes].join(" ");
  const lead = tools[0]?.key;
  const line = useRef<HTMLSpanElement>(null);
  useLineGlide(line, title, lead);
  return (
    <Disclosure
      nested
      wrap
      lineRef={line}
      onOpen={() => {
        setOpened(true);
      }}
      icon={<StateIcon state={state} />}
      title={title}
      summary={
        <>
          <span className="shrink-0 font-medium text-foreground">
            <ToolCount key={lead} count={tools.length} /> tool calls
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
      {opened ? (
        <ul className="-mr-3 flex min-w-0 flex-col items-start gap-1">
          {tools.map((tool) => (
            <li key={tool.key} className="max-w-full min-w-0">
              <ToolCall tool={tool} clipped={clipped.has(tool.key)} />
            </li>
          ))}
        </ul>
      ) : null}
    </Disclosure>
  );
}
