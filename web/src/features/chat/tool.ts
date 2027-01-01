import { particle, t, type Key, type PlainKey } from "../../i18n";
import { isManageOp, readsOnly } from "./manage";
import { ofImages, pictureEnd, pictureReason } from "./pictures";
import {
  errorMessage,
  parseCall,
  parseChannelCommand,
  platformNames,
  type Action,
  type ActionVerb,
} from "./text";
import { changeText, type ToolDetail } from "./toolDetail";

/** The ways one tool call reads. */
type Form =
  /** "Checking time", shown with an ellipsis while it runs. */
  | "doing"
  /** "Checked time". */
  | "done"
  /** "Check time": when its outcome is unknown. */
  | "base"
  /** "Couldn't check time". */
  | "refused";

type NameOf<
  K,
  Ending extends string,
> = K extends `chatTools.${infer Name}.${Ending}` ? `chatTools.${Name}` : never;

type PictureName = "chat.picture.make" | "chat.picture.send";

/**
 * What a tool call does, by the start its texts share: `<name>.<form>` is the
 * key of each, but for a picture, whose keys `PICTURE` has.
 */
type PhraseName = NameOf<Key, "base"> | PictureName;

/** One with a text for when it ran and failed, as in "Tests failed". */
type FailingName = PhraseName & NameOf<Key, "failed">;

/** What a tool call is, parsed from its `ai_tool` text for display only. */
export interface ToolKind {
  readonly phrase: PhraseName;
  /** The `{platform}` in its texts, where they have one, or what it used. */
  readonly platform: string;
  /** The node action, when it is one; never a shell command. */
  readonly action: Action | null;
  /**
   * A shell command: `fixed` as the engine logs one now, its kind and how it
   * ended, with what it was for and its programs only as a checked
   * `ToolDetail`, or `raw` in older logs, with the command and its output.
   * Neither text itself is ever shown.
   */
  readonly shell: "fixed" | "raw" | null;
  /** An agent operation (`/<family> <op>`); its result is only `ok`. */
  readonly agent: boolean;
  /**
   * The engine logs only a failure, never its answer: `/doc` and `/memory`
   * requests and reading a room's recent messages.
   */
  readonly silent: boolean;
  /** Its answer is external, untrusted text. */
  readonly untrusted: boolean;
}

/** A shell command of no kind the engine tells. */
export const COMMAND = "chatTools.shell.command";

/** What a shell command does, by the kind the engine logs as `/shell <op>`. */
const SHELL: Readonly<Record<string, FailingName>> = {
  tests: "chatTools.shell.tests",
  build: "chatTools.shell.build",
  lint: "chatTools.shell.lint",
  status: "chatTools.shell.status",
  diff: "chatTools.shell.diff",
  search: "chatTools.shell.search",
  list: "chatTools.shell.list",
  command: COMMAND,
};

/** Node actions by verb; for computer and browser, any unknown operation. */
const NODE: Readonly<Record<ActionVerb, PhraseName>> = {
  run: COMMAND,
  read: "chatTools.node.read",
  write: "chatTools.node.write",
  computer: "chatTools.node.computer",
  browser: "chatTools.node.browser",
};

/** What `/computer` can do, by the `type` of its request. */
const COMPUTER: Readonly<Record<string, PhraseName>> = {
  screenshot: "chatTools.computer.screen",
  get_desktop_state: "chatTools.computer.screen",
  list_windows: "chatTools.computer.windows",
  get_window_state: "chatTools.computer.window",
  zoom: "chatTools.computer.zoom",
  click: "chatTools.computer.click",
  move: "chatTools.computer.move",
  scroll: "chatTools.computer.scroll",
  type: "chatTools.computer.type",
  key: "chatTools.computer.key",
  hotkey: "chatTools.computer.hotkey",
};

/** What `/browser` can do for the AI, by the name the engine logs. */
const BROWSER: Readonly<Record<string, PhraseName>> = {
  open: "chatTools.browser.open",
  snapshot: "chatTools.browser.snapshot",
  screenshot: "chatTools.browser.screenshot",
  read: "chatTools.browser.read",
  click: "chatTools.browser.click",
  click_at: "chatTools.browser.click",
  hover: "chatTools.browser.hover",
  check: "chatTools.browser.check",
  uncheck: "chatTools.browser.uncheck",
  select: "chatTools.browser.select",
  type: "chatTools.browser.type",
  wait: "chatTools.browser.wait",
  steps: "chatTools.browser.steps",
  script: "chatTools.browser.script",
  fill: "chatTools.browser.fill",
  press: "chatTools.browser.press",
  scroll: "chatTools.browser.scroll",
  tabs: "chatTools.browser.tabs",
  tab: "chatTools.browser.tab",
  new_tab: "chatTools.browser.newTab",
  close_tab: "chatTools.browser.closeTab",
  back: "chatTools.browser.back",
  forward: "chatTools.browser.forward",
  reload: "chatTools.browser.reload",
};

/**
 * The `type` of a `/computer` request, or "" when it has none. The engine
 * also takes exactly `{"action":"screenshot"}` and refuses any other `action`.
 */
function computerOp(request: string): string {
  let value: unknown;
  try {
    value = JSON.parse(request);
  } catch {
    return "";
  }
  if (typeof value !== "object" || value === null) {
    return "";
  }
  if ("action" in value) {
    return value.action === "screenshot" && Object.keys(value).length === 1
      ? "screenshot"
      : "";
  }
  return "type" in value && typeof value.type === "string" ? value.type : "";
}

/** How a node action reads; nothing of its request is ever part of it. */
function nodePhrase({ verb, target }: Action): PhraseName {
  const generic = NODE[verb];
  if (verb !== "computer" && verb !== "browser") {
    return generic;
  }
  const [known, op] =
    verb === "computer" ? [COMPUTER, computerOp(target)] : [BROWSER, target];
  return Object.hasOwn(known, op) ? (known[op] ?? generic) : generic;
}

/** The operations on a platform's connections. */
const CONNECTION: Readonly<Record<string, PhraseName>> = {
  connections: "chatTools.platform.connections",
  channels: "chatTools.platform.channels",
  send: "chatTools.platform.send",
  reply: "chatTools.platform.reply",
  react: "chatTools.platform.react",
  unreact: "chatTools.platform.unreact",
  recent: "chatTools.platform.recent",
  // These ask the platform itself, also for what the engine never kept.
  history: "chatTools.platform.history",
  thread: "chatTools.platform.thread",
  message: "chatTools.platform.message",
  around: "chatTools.platform.around",
  search: "chatTools.platform.search",
  upload: "chatTools.platform.upload",
  attachments: "chatTools.platform.attachments",
  read_file: "chatTools.platform.readFile",
  rich: "chatTools.platform.rich",
  edit: "chatTools.platform.edit",
  delete: "chatTools.platform.delete",
  pin: "chatTools.platform.pin",
  unpin: "chatTools.platform.unpin",
  link: "chatTools.platform.link",
  info: "chatTools.platform.info",
  api: "chatTools.platform.api",
};

/**
 * The operations of the agent's structured tools, as the engine logs them:
 * only `/<family> <op>`, never the request.
 */
const AGENT: Readonly<Record<string, Readonly<Record<string, PhraseName>>>> = {
  doc: {
    context: "chatTools.doc.context",
    read: "chatTools.doc.read",
    search: "chatTools.doc.search",
    create: "chatTools.doc.create",
    edit: "chatTools.doc.edit",
    link: "chatTools.doc.link",
    history: "chatTools.doc.history",
  },
  // A `read`, `edit`, or `link` of the bot's own memory documents or the
  // shared profile of the user: the engine logs it under this name.
  memory: {
    read: "chatTools.memory.read",
    edit: "chatTools.memory.edit",
    link: "chatTools.memory.link",
  },
  chat: {
    title: "chatTools.chat.title",
  },
  room: {
    call: "chatTools.room.call",
  },
  files: {
    list: "chatTools.files.list",
    read: "chatTools.files.read",
  },
  history: {
    search: "chatTools.history.search",
    read: "chatTools.history.read",
  },
  task: {
    create: "chatTools.task.create",
    list: "chatTools.task.list",
    read: "chatTools.task.read",
    update: "chatTools.task.update",
    complete: "chatTools.task.complete",
  },
  schedule: {
    now: "chatTools.schedule.now",
    create: "chatTools.schedule.create",
    list: "chatTools.schedule.list",
    cancel: "chatTools.schedule.cancel",
    upgrade: "chatTools.schedule.upgrade",
  },
  skill: {
    create: "chatTools.skill.create",
    list: "chatTools.skill.list",
    read: "chatTools.skill.read",
    update: "chatTools.skill.update",
    enable: "chatTools.skill.enable",
    disable: "chatTools.skill.disable",
    promote: "chatTools.skill.promote",
    demote: "chatTools.skill.demote",
  },
  mcp: {
    list: "chatTools.mcp.list",
    tools: "chatTools.mcp.tools",
    call: "chatTools.mcp.call",
    query: "chatTools.mcp.query",
  },
  // The others read as `managed` says.
  manage: {
    mcp: "chatTools.manage.mcp",
    mcp_oauth: "chatTools.manage.mcpOauth",
    change_mcp: "chatTools.manage.changeMcp",
  },
  // Steps with pictures.
  images: {
    send: "chat.picture.send",
    generate: "chat.picture.make",
  },
  discord: CONNECTION,
  slack: CONNECTION,
  web: {
    search: "chatTools.web.search",
    read: "chatTools.web.read",
  },
  webhook: {
    connections: "chatTools.webhook.connections",
    send: "chatTools.webhook.send",
  },
  nodes: {
    list: "chatTools.nodes.list",
    capabilities: "chatTools.nodes.capabilities",
  },
  // Commands that run on while the reply goes on; each ends in a `job_done`.
  job: {
    start: "chatTools.job.start",
    list: "chatTools.job.list",
    read: "chatTools.job.read",
    stop: "chatTools.job.stop",
  },
  bots: {
    list: "chatTools.bots.list",
    send: "chatTools.bots.send",
    delegate: "chatTools.bots.delegate",
    status: "chatTools.bots.status",
    cancel: "chatTools.bots.cancel",
  },
  notify: {
    list: "chatTools.notify.list",
    send: "chatTools.notify.send",
  },
};

/**
 * What a step used, by the kind of tool alone (`/<kind>`), which is all that is
 * told of one in a friend or group chat. Those of a node are in `NODE`.
 */
const USED: Readonly<Record<string, PlainKey>> = {
  acp: "chatTools.kind.workers",
  ask: "chatTools.kind.questions",
  bots: "chatTools.kind.bots",
  discord: "chatTools.kind.discord",
  doc: "chatTools.kind.documents",
  files: "chatTools.kind.files",
  friends: "chatTools.kind.friends",
  history: "chatTools.kind.history",
  images: "chatTools.kind.pictures",
  job: "chatTools.kind.jobs",
  manage: "chatTools.kind.settings",
  mcp: "chatTools.kind.mcp",
  nodes: "chatTools.kind.nodes",
  notify: "chatTools.kind.notifications",
  reaction: "chatTools.kind.reactions",
  schedule: "chatTools.kind.schedules",
  secrets: "chatTools.kind.secrets",
  skill: "chatTools.kind.skills",
  slack: "chatTools.kind.slack",
  task: "chatTools.kind.tasks",
  thread: "chatTools.kind.thread",
  web: "chatTools.kind.web",
  webhook: "chatTools.kind.webhooks",
};

const KIND = /^\/([a-z]+)$/u;

/** How a step reads of which only the kind of tool is known. */
function usedKind(text: string): Pick<ToolKind, "phrase" | "platform"> | null {
  const [, kind = ""] = KIND.exec(text) ?? [];
  if (Object.hasOwn(NODE, kind)) {
    return { phrase: NODE[kind as ActionVerb], platform: "" };
  }
  const used = Object.hasOwn(USED, kind) ? USED[kind] : undefined;
  return used === undefined
    ? null
    : { phrase: "chatTools.used", platform: particle(t(used), "을", "를") };
}

const PICTURE: Readonly<Record<PictureName, Readonly<Record<Form, PlainKey>>>> =
  {
    "chat.picture.send": {
      doing: "chat.picture.send.doing",
      done: "chat.picture.send.done",
      base: "chat.picture.send",
      refused: "chat.picture.send.failed",
    },
    "chat.picture.make": {
      doing: "chat.picture.make.doing",
      done: "chat.picture.make.done",
      base: "chat.picture.make",
      refused: "chat.picture.failed",
    },
  };

/** A `/manage` request that ran without an approval. */
function managed(op: string): PhraseName | undefined {
  if (!isManageOp(op)) {
    return undefined;
  }
  return readsOnly(op)
    ? "chatTools.settings.check"
    : "chatTools.settings.change";
}

/**
 * A bot of a group bringing in other members, with the IDs of those it
 * called, or none when the engine refused the call.
 */
const ROOM_CALL = /^\/room call(?: [0-9]+)*$/u;

/**
 * Whether an `ai_tool` text is a step a reply takes to bring in other
 * members of a group, whose own replies then show. Such a step stays out of
 * the conversation while it runs and once it answers; it shows only when it
 * fails or its reply ends before it does.
 */
export function quiet(text: string): boolean {
  return ROOM_CALL.test(text);
}

const AGENT_TOOL = /^\/([a-z]+) ([a-z_]+)$/u;

/** Any shell call, malformed ones included, so none is shown as written. */
const SHELL_CALL = /^\s*\/(run|shell)(?![a-z])/u;

/** The kind of a shell command, or the general one when it is not known. */
function shellPhrase(text: string): PhraseName {
  const [, family, op = ""] = AGENT_TOOL.exec(text) ?? [];
  return family === "shell" && Object.hasOwn(SHELL, op)
    ? (SHELL[op] ?? COMMAND)
    : COMMAND;
}

/** Reads an `ai_tool` text the way the engine logs it; anything else is an action. */
export function toolKind(text: string): ToolKind {
  const [, shell] = SHELL_CALL.exec(text) ?? [];
  const action = shell === undefined ? parseCall(text) : null;
  const plain = {
    action,
    platform: "",
    shell: null,
    agent: false,
    silent: false,
    untrusted: false,
  };
  const used = usedKind(text);
  if (used !== null) {
    return { ...plain, ...used };
  }
  if (shell !== undefined) {
    return {
      ...plain,
      shell: shell === "run" ? "raw" : "fixed",
      phrase: shellPhrase(text),
    };
  }
  if (action !== null) {
    return { ...plain, phrase: nodePhrase(action) };
  }
  const channel = parseChannelCommand(text);
  if (channel !== null) {
    const recent = channel.verb === "recent";
    return {
      ...plain,
      platform: platformNames[channel.platform],
      silent: recent,
      untrusted: recent,
      phrase:
        channel.verb === "say"
          ? "chatTools.platform.roomSay"
          : channel.verb === "react"
            ? "chatTools.platform.roomReact"
            : "chatTools.platform.roomRead",
    };
  }
  const [, family = "", op = ""] =
    AGENT_TOOL.exec(ROOM_CALL.test(text) ? "/room call" : text) ?? [];
  const known = Object.hasOwn(AGENT, family) ? AGENT[family] : undefined;
  const named =
    known !== undefined && Object.hasOwn(known, op)
      ? known[op]
      : family === "manage"
        ? managed(op)
        : undefined;
  const agent = named !== undefined;
  return {
    ...plain,
    platform:
      family === "discord" || family === "slack" ? platformNames[family] : "",
    agent,
    silent: agent && (family === "doc" || family === "memory"),
    phrase: named ?? "chatTools.unknown",
  };
}

/** What a memory step is about, by the `scope` the engine logs. */
const SCOPES: Readonly<Record<string, PlainKey>> = {
  soul: "chatTools.scope.soul",
  user: "chatTools.scope.user",
  memory: "chatTools.scope.memory",
  thread: "chatTools.scope.thread",
  // All a bot starts from, which `/doc context` reads at once.
  context: "chatTools.scope.context",
};

/** A memory scope in words, or undefined for one the app does not know. */
export function scopeName(scope: string): string | undefined {
  const key = Object.hasOwn(SCOPES, scope) ? SCOPES[scope] : undefined;
  return key === undefined ? undefined : t(key);
}

/** The programs a shell command ran, on one line, if the engine names any. */
export function programsOf({ programs, more }: ToolDetail): string | undefined {
  const names = programs?.join(", ");
  return names !== undefined && more === true ? `${names}, …` : names;
}

/** What a call was about, on one line, or null when nothing is known. */
export function targetOf(detail: ToolDetail): string | null {
  const {
    service,
    tool,
    scope,
    host,
    query,
    sources,
    page,
    continued,
    purpose,
    change,
  } = detail;
  const parts = [
    change === undefined ? undefined : changeText(change),
    purpose ?? programsOf(detail),
    query ?? sources?.join(", "),
    service,
    tool,
    scope === undefined ? undefined : scopeName(scope),
    host,
    page === undefined
      ? undefined
      : t("chatTools.target.page", { page: String(page) }),
    continued === true ? t("chatTools.target.continued") : undefined,
  ].filter((part) => part !== undefined);
  return parts.length === 0 ? null : parts.join(" · ");
}

/** An MCP call: as logged for a step, or the text asking to approve one. */
const MCP_CALL = /^\/mcp call(?= |$)/u;

/**
 * Whether `result` tells that the MCP tool `action` called ran and failed.
 * The engine logs only that; what the tool answered goes to the AI alone.
 */
export function mcpFailed(action: string, result: string): boolean {
  return result === "MCP tool failed" && MCP_CALL.test(action);
}

/** The status line a node ends a command's output with. */
const STATUS_LINE =
  /(?:^|\n)\[(?:exit status (-?\d+)|terminated(?: by signal \d+)?)\]$/u;

/**
 * How a shell command ended, from its `result`; `ended` when that does not
 * tell. Raw output can say anything, so only its last line, which the node
 * writes, counts, or the start of an error of the node itself.
 */
export function shellEnd(
  shell: "fixed" | "raw",
  result: string,
): "done" | "failed" | "ended" {
  if (shell === "fixed") {
    return result === "Command succeeded"
      ? "done"
      : result === "Command failed"
        ? "failed"
        : "ended";
  }
  const status = STATUS_LINE.exec(result);
  if (status !== null) {
    return status[1] === "0" ? "done" : "failed";
  }
  return result.startsWith("error: ") ? "failed" : "ended";
}

/** The engine's fault codes for a node action. */
const FAULTS: Readonly<Record<string, true>> = {
  unavailable: true,
  forbidden: true,
  invalid: true,
  limited: true,
  conflict: true,
  unauthorized: true,
};

/** Why a shell command did not run; "" for any other text, maybe private. */
export function shellErrorMessage(code: string): string {
  return Object.hasOwn(FAULTS, code) ? errorMessage(code) : "";
}

/**
 * Why an agent operation, `action` as logged or approved, failed, from its
 * fault code; unknown codes stay visible.
 */
export function agentErrorMessage(code: string, action = ""): string {
  if (ofImages(action)) {
    const { why } = pictureEnd({ kind: "error", text: code });
    return pictureReason(why ?? "");
  }
  switch (code) {
    case "invalid":
      return t("chatTools.fault.invalid");
    case "forbidden":
      return t("chatTools.fault.forbidden");
    case "conflict":
      return t("chatTools.fault.conflict");
    case "limited":
      return t("chatTools.fault.limited");
    case "unavailable":
      return t("chatTools.fault.unavailable");
    case "unauthorized":
      return t("chatTools.fault.unauthorized");
    default:
      return t("chatTools.fault.other", { code });
  }
}

/** How the call reads in that form. */
export function phraseText(
  { phrase, platform }: Pick<ToolKind, "phrase" | "platform">,
  form: Form,
): string {
  return phrase === "chat.picture.make" || phrase === "chat.picture.send"
    ? t(PICTURE[phrase][form])
    : t(`${phrase}.${form}`, { platform });
}

const FAILING: ReadonlySet<PhraseName> = new Set<FailingName>([
  ...Object.values(SHELL),
  "chatTools.mcp.call",
]);

function fails(phrase: PhraseName): phrase is FailingName {
  return FAILING.has(phrase);
}

/** How a failed call reads: "Tests failed" if it `ran`, else "Couldn't …". */
export function failedText(kind: ToolKind, ran: boolean): string {
  return ran && fails(kind.phrase)
    ? t(`${kind.phrase}.failed`)
    : phraseText(kind, "refused");
}
