import {
  Ban,
  CircleAlert,
  CircleCheck,
  CircleDashed,
  LoaderCircle,
  ShieldAlert,
} from "lucide-react";
import { Fragment, memo, useState } from "react";

import { t, tx, useLocale, type PlainKey } from "../../i18n";
import { cn } from "../../ui";
import type { Shot } from "../screen/shots";
import { ActivityBot, ActivityLine } from "./ActivityRow";
import { Arrival } from "./Arrival";
import { Disclosure } from "./Disclosure";
import { ErrorLine, Outcome } from "./Outcome";
import {
  DRAW,
  ofImages,
  pictureAccount,
  pictureEnd,
  triedAccounts,
} from "./pictures";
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
  failedText,
  mcpFailed,
  phraseText,
  programsOf,
  shellEnd,
  shellErrorMessage,
  targetOf,
  toolKind,
  type ToolKind,
} from "./tool";
import { ToolCount } from "./ToolCount";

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
  // Of the steps in a friend or group chat no more is told.
  if (outcome.kind === "error" && text === "") {
    return "";
  }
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
      return agentErrorMessage(text, action);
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
function informs(text: string, action: string, kind: ToolKind): boolean {
  // Of a picture, the facts tell it in words.
  if (kind.shell !== null || ofImages(action)) {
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
 * What the AI gave the action, in full: the new contents of a file, whose path
 * is on the line, or the message for a room, or a change of croffle itself as
 * it was asked for. Null for any other call, whose request is internal or,
 * like a shell command, may be private, and is never shown.
 */
function givenOf(tool: Tool, { action }: ToolKind): string | null {
  if (action === null) {
    const command = parseChannelCommand(tool.action);
    return command?.verb === "say"
      ? command.text
      : (tool.detail?.request ?? null);
  }
  return action.verb === "computer" || action.verb === "browser"
    ? null
    : action.contents;
}

/** What the line says of the call, without what is missing about it. */
function labelOf({ outcome }: Tool, kind: ToolKind, state: State) {
  switch (state) {
    case "running":
      return `${phraseText(kind, "doing")}…`;
    case "done":
    case "ended":
      return phraseText(kind, "done");
    case "failed":
      // A `result` tells of one that ran, an `error` of one refused.
      return failedText(kind, outcome?.kind === "result");
    case "stopped":
    case "interrupted":
    case "unknown":
    case "clipped":
      return phraseText(kind, "base");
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
const SUFFIX: Readonly<Partial<Record<State, PlainKey>>> = {
  stopped: "chatTools.suffix.stopped",
  interrupted: "chatTools.suffix.replyFailed",
  unknown: "chatTools.suffix.noResult",
  ended: "chatTools.suffix.unclear",
};

/** "850 ms", "2.3 s", or "2 min 5 s". */
function duration(ms: number): string {
  if (ms < 1000) {
    return ms < 1
      ? t("chatTools.time.none")
      : t("chatTools.time.ms", { ms: String(Math.round(ms)) });
  }
  const tenths = Math.round(ms / 100);
  if (tenths < 600) {
    return t("chatTools.time.seconds", { seconds: (tenths / 10).toFixed(1) });
  }
  const seconds = Math.round(ms / 1000);
  return t("chatTools.time.minutes", {
    minutes: String(Math.floor(seconds / 60)),
    seconds: String(seconds % 60),
  });
}

/** Who made a picture, who did not and why, and whether it was changed. */
function pictureFacts(
  { action, outcome }: Tool,
  accounts: ReadonlyMap<number, string>,
): string[] {
  if (action !== DRAW || outcome === null) {
    return [];
  }
  const end = pictureEnd(outcome);
  const tried = triedAccounts(end, accounts);
  return [
    ...(end.account === null
      ? []
      : [
          t("chat.picture.fact.account", {
            account: pictureAccount(end.account, accounts),
          }),
        ]),
    ...(tried === null
      ? []
      : [
          t(
            end.why === null
              ? "chat.picture.fact.passed"
              : "chat.picture.fact.tried",
            { accounts: tried },
          ),
        ]),
    ...(end.reduced ? [t("chat.picture.reduced")] : []),
  ];
}

/**
 * What the log safely tells of a call beyond its line, which already says what
 * it did, what for or to what (see `targetOf`), and how it went: the sites a
 * search found, the programs of a command with a purpose, and who made a
 * picture.
 */
function factsOf(tool: Tool, accounts: ReadonlyMap<number, string>): string[] {
  const { detail = {} } = tool;
  const programs =
    detail.purpose === undefined ? undefined : programsOf(detail);
  return [
    ...(detail.query === undefined ? [] : (detail.sources ?? [])),
    ...(programs === undefined ? [] : [programs]),
    ...pictureFacts(tool, accounts),
  ];
}

/** Those on one line, then how long it took. */
function Facts({
  facts,
  elapsedMs,
}: {
  readonly facts: readonly string[];
  readonly elapsedMs: number | undefined;
}) {
  return (
    <p data-slot="tool-facts" className="min-w-0 wrap-anywhere">
      {facts.map((fact, index) => (
        <Fragment key={fact}>
          {index === 0 ? null : " · "}
          <span className="font-medium text-foreground">
            <PlainText text={fact} strict />
          </span>
        </Fragment>
      ))}
      {elapsedMs === undefined ? null : (
        <>
          {facts.length === 0 ? null : " · "}
          <span className="tabular-nums">
            {t("chatTools.took", { time: duration(elapsedMs) })}
          </span>
        </>
      )}
    </p>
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

/** A step that is done, among the others of its group: nothing to look at. */
const DONE_STEP = <span aria-hidden="true" className="activity-dot" />;

const NO_ACCOUNTS: ReadonlyMap<number, string> = new Map();

interface CallProps {
  readonly tool: Tool;
  /** What each AI account is called, by its ID; without those not known. */
  readonly accounts?: ReadonlyMap<number, string> | undefined;
  /** Its outcome may lie past the loaded messages, so no progress shows. */
  readonly clipped: boolean;
  /** The screenshot the AI got from it, if this page has it. */
  readonly shot?: Shot | undefined;
}

/**
 * An action the AI ran during its turn without needing approval: one quiet
 * line that says what it is doing or did, and to what: a file, or the
 * service, tool, page, memory, site, or changed setting the engine logs with it. Of a shell
 * command that is what the AI says it is for, else the programs the engine
 * recognized in it. It opens only when there is more to read, which then never
 * repeats the line: what else is known of it and how long it took, the contents
 * or message it was given, with hidden characters revealed, its output, or why
 * it failed. A line too long for the screen shows whole once it is open. How
 * the AI asked for it is never shown, nor is a shell command itself or its
 * output, also from logs that still hold them.
 * A screenshot the AI got from it is among what there is to read, and loads
 * only while the call and the list it is in are both open.
 * Messages read from a room are marked as untrusted. Tools whose answers the
 * engine never logs read as done once the turn goes on or finishes; a turn
 * stopped or failed before any outcome says so instead.
 */
export function ToolCall({
  tool,
  accounts = NO_ACCOUNTS,
  clipped,
  shot,
}: CallProps) {
  const kind = toolKind(tool.action);
  const { action } = kind;
  const { outcome } = tool;
  const state = stateOf(tool, kind, clipped);
  const label = labelOf(tool, kind, state);
  const icon = state === "done" ? DONE_STEP : <StateIcon state={state} />;
  const named = cn("font-medium", state !== "done" && "text-foreground");
  const given = givenOf(tool, kind);
  const failure = failureOf(tool, kind);
  const output =
    outcome !== null &&
    failure === null &&
    informs(outcome.text, tool.action, kind)
      ? outcome
      : null;
  const ending = SUFFIX[state];
  const suffix = ending === undefined ? undefined : `· ${t(ending)}`;
  const { detail, elapsedMs } = tool;
  const facts = factsOf(tool, accounts);
  // The path, or what else it was about, on one line.
  const path =
    action === null || action.verb === "computer" || action.verb === "browser"
      ? null
      : action.target;
  const target = path ?? (detail === undefined ? null : targetOf(detail));
  const mono =
    path !== null ||
    (detail?.programs !== undefined && detail.purpose === undefined);
  const words = (
    <>
      <span className={cn(named)}>{label}</span>
      {target === null ? null : (
        <>
          {" "}
          <span className={cn("ml-1", mono && "font-mono")}>
            <PlainText text={target} strict />
          </span>
        </>
      )}
    </>
  );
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
  if (
    facts.length === 0 &&
    elapsedMs === undefined &&
    given === null &&
    !failure &&
    output === null &&
    shot === undefined
  ) {
    // While it runs it may yet get something to open, so it is as high as then.
    const cut = state === "running" && target !== null;
    return (
      // It opens nothing, so it wraps rather than hide a part.
      <p
        data-slot="tool-status"
        title={cut ? line : undefined}
        className="flex text-xs text-muted-foreground"
      >
        <ActivityLine icon={icon}>
          <span
            className={cn("min-w-0 py-2", cut ? "truncate" : "wrap-anywhere")}
          >
            {words}
            {suffix === undefined ? null : ` ${suffix}`}
          </span>
        </ActivityLine>
      </p>
    );
  }
  return (
    <Disclosure
      row
      icon={icon}
      title={line}
      summary={
        // The target is cut first: what happened to it stays whole beside it.
        <>
          <span
            className="
              min-w-0 truncate py-2
              group-open:wrap-anywhere group-open:whitespace-normal
            "
          >
            {words}
          </span>
          {suffix === undefined ? null : (
            <>
              {" "}
              <span className="shrink-0">{suffix}</span>
            </>
          )}
        </>
      }
    >
      {() => (
        <>
          {facts.length === 0 && elapsedMs === undefined ? null : (
            <Facts facts={facts} elapsedMs={elapsedMs} />
          )}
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
              <span className="font-medium">
                {t("chatTools.outcome.untrusted")}
              </span>
            </p>
          ) : null}
          {output === null ? null : (
            // Always verbatim: text read from a room may look like a delivery.
            <Outcome outcome={{ ...output, channel: false }} heading={false} />
          )}
          {shot === undefined ? null : <ShotStrip shot={shot} />}
        </>
      )}
    </Disclosure>
  );
}

const ToolRow = memo(function ToolRow({
  arriving,
  tool,
  accounts,
  clipped,
  shot,
  below,
}: CallProps & {
  readonly arriving: boolean;
  /** Another step, or more activity, stands right below it. */
  readonly below: boolean;
}) {
  useLocale();
  return (
    <li
      data-above
      data-below={below || undefined}
      data-dot={
        stateOf(tool, toolKind(tool.action), clipped) === "done" || undefined
      }
      className="activity-node"
    >
      <Arrival arriving={arriving} effect="fade">
        <ToolCall
          tool={tool}
          accounts={accounts}
          clipped={clipped}
          shot={shot}
        />
      </Arrival>
    </li>
  );
});

interface GroupProps extends Pick<CallProps, "accounts"> {
  /** The bot whose calls they are, where that has to show. */
  readonly bot?: string | null;
  /** More activity stands right below them. */
  readonly below: boolean;
  readonly tools: readonly Tool[];
  /** Keys of calls whose outcome may lie past the loaded messages. */
  readonly clipped: ReadonlySet<string>;
  /** The screenshots this page has, by the key of their call. */
  readonly shots: ReadonlyMap<string, Shot>;
  /** Whether the call with that key comes in in sight. */
  readonly arrives: (key: string) => boolean;
}

function ToolList({
  tools,
  accounts,
  clipped,
  shots,
  arrives,
  below,
}: GroupProps) {
  // Calls that came in while closed are just there when the list opens.
  const [through] = useState(() => tools.at(-1)?.key);
  const last = tools.findIndex((tool) => tool.key === through);
  return (
    <ul>
      {tools.map((tool, index) => (
        <ToolRow
          key={tool.key}
          arriving={index > last && arrives(tool.key)}
          tool={tool}
          accounts={accounts}
          clipped={clipped.has(tool.key)}
          shot={shots.get(tool.key)}
          below={below || index < tools.length - 1}
        />
      ))}
    </ul>
  );
}

/**
 * What a group says of its calls that are neither plainly done nor failed, in
 * this order: what went wrong comes first. A failure is told apart from these,
 * as only that of the last call counts.
 */
const NOTES: readonly (readonly [State, (count: number) => string])[] = [
  ["stopped", (count) => t("chatTools.note.stopped", { count })],
  ["interrupted", () => t("chatTools.suffix.replyFailed")],
  ["unknown", (count) => t("chatTools.note.noResult", { count })],
  ["ended", (count) => t("chatTools.note.unclear", { count })],
  ["clipped", (count) => t("chatTools.note.clipped", { count })],
  [
    "running",
    (count) =>
      count === 1
        ? t("chatTools.note.running")
        : t("chatTools.note.runningMany", { count }),
  ],
];

/**
 * Consecutive tool calls of one bot, also a single one, under one quiet line:
 * how many there are, and any that still run, were cut short, or have no known
 * outcome. It looks failed only when its last call did, in the order they were
 * made, and none still runs: the bot got past an earlier failure, which shows
 * on that call's own line. Closed at first, it opens to each call in order.
 * It stays as the user left it while calls are added, until the chat is left
 * (see `foldToolCalls` in Conversation). As the number changes it slides, and a
 * call that comes in sight fades in.
 * The screenshot the AI got from a call is inside that call.
 */
export function ToolCallGroup(props: GroupProps) {
  useLocale();
  const { tools, clipped, bot = null, below } = props;
  const counts = new Map<State, number>();
  let last: State = "done";
  let latest = -1n;
  for (const tool of tools) {
    const state = stateOf(tool, toolKind(tool.action), clipped.has(tool.key));
    counts.set(state, (counts.get(state) ?? 0) + 1);
    // The key is the cursor of the call. A quiet step joins the group only as
    // its failure is logged, so it can stand after calls made later.
    const cursor = BigInt(tool.key);
    if (cursor > latest) {
      latest = cursor;
      last = state;
    }
  }
  let state: State;
  if (counts.has("running")) {
    state = "running";
  } else if (last === "failed") {
    state = "failed";
  } else {
    state = NOTES.find(([noted]) => counts.has(noted))?.[0] ?? "done";
  }
  const notes = NOTES.flatMap(([noted, say]) => {
    const count = counts.get(noted);
    return count === undefined ? [] : [`· ${say(count)}`];
  });
  if (state === "failed") {
    const failure =
      tools.length === 1 ? t("chat.tools.failed") : t("chat.tools.lastFailed");
    notes.unshift(`· ${failure}`);
  }
  const count = tools.length;
  const title = [
    t("chatTools.calls", { count, shown: String(count) }),
    ...notes,
  ].join(" ");
  const lead = tools[0]?.key;
  return (
    <Disclosure
      row
      nested
      below={below}
      icon={<StateIcon state={state} />}
      title={title}
      end={bot === null ? undefined : <ActivityBot name={bot} />}
      summary={
        <span className="min-w-0 truncate">
          <span className="font-medium text-foreground">
            {tx("chatTools.calls", {
              count,
              shown: <ToolCount key={lead} count={count} />,
            })}
          </span>
          {notes.map((note) => (
            <Fragment key={note}> {note}</Fragment>
          ))}
        </span>
      }
    >
      {() => <ToolList {...props} />}
    </Disclosure>
  );
}
