/**
 * Coding sessions (`/acp`, ADR 0423), which the app calls work: what the
 * engine tells of them, and how their screen groups it (ADR 0436).
 */

export type WorkState =
  | "starting"
  | "running"
  | "bot_question"
  | "question"
  | "approval"
  | "stopping"
  | "done"
  | "failed"
  | "stopped";

/** One session as a list has it. */
export interface Work {
  readonly id: number;
  /** What the bot called it: untrusted text. */
  readonly title: string;
  /** The coding agent, such as "Claude Code". */
  readonly agent: string;
  readonly botId: number;
  /** Null once its node is gone. */
  readonly node: string | null;
  readonly state: WorkState;
  /** It goes on only once the user decided or answered. */
  readonly needsUser: boolean;
  readonly startedAtMs: number;
  readonly elapsedMs: number;
  readonly canInstruct: boolean;
  /** Further instructions that wait for their turn. */
  readonly queued: number;
  /** The chat its bot started it in, then every chat it belongs to. */
  readonly chatId: number;
  readonly chats: readonly number[];
}

/** What it waits for the user with. */
export interface Pending {
  readonly id: number;
  /** `start` and `approval` ask to allow something, `question` for words. */
  readonly kind: "start" | "approval" | "question";
  readonly text: string;
}

/** One line of what went on; its body is asked for apart. */
export interface Step {
  readonly id: number;
  /** As in docs/rpc.md; one this app does not know shows as its summary. */
  readonly kind: string;
  /** The start of its body; empty for a diff and for output. */
  readonly summary: string;
  readonly file: string | null;
  readonly added: number | null;
  readonly removed: number | null;
  /** Of the whole body in bytes, also where only a part is kept. */
  readonly size: number;
  /** Lines of output that is kept whole, else null. */
  readonly lines: number | null;
  readonly cut: boolean;
  readonly reason: string | null;
}

/** A file it changed, with the steps that hold its edits, oldest first. */
export interface ChangedFile {
  readonly file: string;
  readonly added: number;
  readonly removed: number;
  readonly edits: number;
  /** Not all where there are very many. */
  readonly steps: readonly number[];
}

export interface Changed {
  readonly files: number;
  readonly added: number;
  readonly removed: number;
}

export interface WorkDetail {
  readonly work: Work;
  readonly folder: string;
  readonly task: string;
  /** What it said last once it is done, or a code of why it ended. */
  readonly result: string | null;
  readonly pending: Pending | null;
  readonly links: readonly { readonly id: number; readonly title: string }[];
  readonly steps: readonly Step[];
  /** Older steps were left out. */
  readonly more: boolean;
  readonly changed: Changed;
  /** The latest of them only. */
  readonly files: readonly ChangedFile[];
}

/** One body, cut by the engine where it is very long. */
export interface Body {
  readonly text: string;
  readonly size: number;
  readonly cut: boolean;
}

const STATES: Readonly<Record<WorkState, "active" | "ended">> = {
  starting: "active",
  running: "active",
  bot_question: "active",
  question: "active",
  approval: "active",
  stopping: "active",
  done: "ended",
  failed: "ended",
  stopped: "ended",
};

export function isWorkState(value: unknown): value is WorkState {
  return typeof value === "string" && Object.hasOwn(STATES, value);
}

export function isOver(state: WorkState): boolean {
  return STATES[state] === "ended";
}

/** A tool it used, with what came of it. */
export interface Tool {
  /** Null where only its output or its edits are known. */
  readonly step: Step | null;
  readonly output: Step | null;
  readonly edits: readonly Step[];
}

/** What the timeline draws: the tools used in a row, or one other step. */
export type Entry =
  | { readonly kind: "tools"; readonly id: number; readonly tools: Tool[] }
  | {
      readonly kind: "step";
      readonly id: number;
      readonly step: Step;
      /** The question an answer is to, or the request a decision is about. */
      readonly about: Step | null;
    };

/** What answers a question or decides a request. */
const ANSWERS: Readonly<Record<string, string>> = {
  bot_answer: "question",
  user_answer: "question",
  approved: "approval",
  auto_approved: "approval",
  denied: "approval",
};

/** A step of its plan, which its agent tells with each change of the plan. */
const PLANNED = /^(pending|in_progress|completed): /u;

export function plan(
  summary: string,
): { readonly state: string; readonly text: string } | null {
  const [head, state] = PLANNED.exec(summary) ?? [];
  return head === undefined || state === undefined
    ? null
    : { state, text: summary.slice(head.length) };
}

/**
 * Groups `steps` for the timeline. What waits in a plan is left out: each
 * change of it would repeat all that is still to be done.
 */
export function entriesOf(steps: readonly Step[]): readonly Entry[] {
  const entries: Entry[] = [];
  let tools: { step: Step | null; output: Step | null; edits: Step[] }[] = [];
  let asked: Step | null = null;
  const inTools = (step: Step) => {
    if (tools.length === 0) {
      tools = [];
      entries.push({ kind: "tools", id: step.id, tools });
    }
  };
  for (const step of steps) {
    if (step.kind === "step") {
      const planned = plan(step.summary);
      if (planned?.state === "pending") continue;
      if (planned === null) {
        inTools(step);
        tools.push({ step, output: null, edits: [] });
        continue;
      }
    } else if (step.kind === "output" || step.kind === "diff") {
      inTools(step);
      let last = tools.at(-1);
      if (last === undefined || (step.kind === "output" && last.output)) {
        last = { step: null, output: null, edits: [] };
        tools.push(last);
      }
      if (step.kind === "output") last.output = step;
      else last.edits.push(step);
      continue;
    }
    tools = [];
    if (step.kind === "question" || step.kind === "approval") {
      asked = step;
      entries.push({ kind: "step", id: step.id, step, about: null });
      continue;
    }
    const answers = ANSWERS[step.kind];
    const about =
      answers !== undefined && asked?.kind === answers ? asked : null;
    // The answer says what was asked, so one row stands for both.
    if (about !== null) {
      entries.splice(
        entries.findLastIndex(({ id }) => id === about.id),
        1,
      );
      asked = null;
    }
    entries.push({ kind: "step", id: step.id, step, about });
  }
  return entries;
}

/** `file` by its name and its folder, the latter within the work's own. */
export function splitPath(
  file: string,
  folder: string,
): { readonly name: string; readonly dir: string } {
  const path = file.replaceAll("\\", "/");
  const root = folder.replaceAll("\\", "/").replace(/^\.?\/|\/$/gu, "");
  const at = root === "" || root === "." ? -1 : path.indexOf(`/${root}/`);
  const inside = at < 0 ? path : path.slice(at + root.length + 2);
  const cut = inside.lastIndexOf("/");
  return {
    name: inside.slice(cut + 1),
    dir: inside.slice(0, Math.max(0, cut)),
  };
}

/** What is to be allowed, in the parts its card shows. */
export interface Request {
  /** `command` runs in a shell; `start` begins the work; `tool` is any other. */
  readonly kind: "command" | "start" | "tool";
  /** Of a `tool`. */
  readonly tool: string;
  /** All that is allowed, but for `note`, character by character. */
  readonly exact: string;
  /** The agent's own words for it. */
  readonly note: string | null;
}

/**
 * Takes the request of `pending` apart. Nothing is left out: what has no
 * place of its own follows in `exact`, and text in another form is in there
 * as it came.
 */
export function requestOf({ kind, text }: Pending): Request {
  if (kind === "start") return { kind, tool: "", exact: text, note: null };
  const whole = { kind: "tool", tool: "", exact: text, note: null } as const;
  const [, tool, json] = /^(\S+) (\{.*\})$/su.exec(text) ?? [];
  if (tool === undefined || json === undefined) return whole;
  let fields: unknown;
  try {
    fields = JSON.parse(json);
  } catch {
    return whole;
  }
  if (typeof fields !== "object" || fields === null) return whole;
  const { command, description, ...rest } = fields as Readonly<
    Record<string, unknown>
  >;
  if (tool !== "Bash" || typeof command !== "string") {
    return { ...whole, tool, exact: JSON.stringify(fields, null, 2) };
  }
  const note = typeof description === "string" ? description : null;
  const others = Object.entries(
    note === null && description !== undefined
      ? { description, ...rest }
      : rest,
  ).map(([name, value]) => `${name}: ${JSON.stringify(value)}`);
  return {
    kind: "command",
    tool,
    exact: [command, ...(others.length === 0 ? [] : ["", ...others])].join(
      "\n",
    ),
    note: note?.trim() === "" ? null : note,
  };
}

/** The command in the start of a request, which may break off anywhere. */
export function commandIn(summary: string): string {
  const [, raw] =
    /^Bash \{.*?"command":"((?:[^"\\]|\\.)*)/su.exec(summary) ?? [];
  if (raw === undefined) return summary;
  try {
    return String(JSON.parse(`"${raw}"`));
  } catch {
    return raw;
  }
}

export interface Option {
  readonly label: string;
  readonly detail: string;
  /** What is sent when it is chosen. */
  readonly answer: string;
  readonly recommended: boolean;
}

export interface Question {
  readonly title: string;
  readonly options: readonly Option[];
}

const RECOMMENDED = /\((?:recommended|추천)\)\s*$/iu;

/**
 * The question and, after it, the choices its agent offers, one on each line
 * as `- label: detail`. Anything else is a question without choices.
 */
export function questionOf(text: string): Question {
  const lines = text.split("\n");
  let first = lines.length;
  while (first > 1 && (lines[first - 1] ?? "").startsWith("- ")) first -= 1;
  return {
    title: lines.slice(0, first).join("\n").trim(),
    options: lines.slice(first).map((line) => {
      const option = line.slice(2);
      const at = option.indexOf(": ");
      const name = at < 0 ? option.replace(/:\s*$/u, "") : option.slice(0, at);
      const detail = at < 0 ? "" : option.slice(at + 2).trim();
      const recommended = RECOMMENDED.test(name);
      return {
        label: recommended ? name.replace(RECOMMENDED, "").trimEnd() : name,
        detail,
        // A label with a colon of its own cannot be told apart.
        answer: detail.includes(": ") ? option : name,
        recommended,
      };
    }),
  };
}

/** The lines of `text`, without an empty one after its last. */
export function linesOf(text: string): readonly string[] {
  if (text === "") return [];
  return (text.endsWith("\n") ? text.slice(0, -1) : text).split("\n");
}

const encoder = new TextEncoder();

/** How long `text` is for the engine, in bytes of UTF-8. */
export function bytesOf(text: string): number {
  return encoder.encode(text).length;
}
