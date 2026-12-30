import { t } from "../../i18n";
import { isManageOp, manageText } from "./manage";
import { ofImages, pictureEnd, pictureReason } from "./pictures";
import {
  errorMessage,
  parseCall,
  parseChannelCommand,
  platformNames,
  type Action,
  type ActionVerb,
} from "./text";
import type { ToolDetail } from "./toolDetail";

/** How one tool call reads: while it runs, once done, and as a plain request. */
export interface Phrase {
  /** "Checking time", shown with an ellipsis while it runs. */
  readonly doing: string;
  /** "Checked time". */
  readonly done: string;
  /** "Check time": when its outcome is unknown, and in "Couldn't check time". */
  readonly base: string;
  /** "Tests failed": when it ran and failed; else "Couldn't …" says it. */
  readonly failed?: string;
  /** The whole "Couldn't …", where the base alone does not make it. */
  readonly refused?: string;
}

/** What a tool call is, parsed from its `ai_tool` text for display only. */
export interface ToolKind {
  readonly phrase: Phrase;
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

const phrase = (doing: string, done: string, base: string): Phrase => ({
  doing,
  done,
  base,
});

/** A shell command of no kind the engine tells. */
export const COMMAND: Phrase = {
  ...phrase("Running a command", "Ran a command", "Run a command"),
  failed: "Command failed",
};

/** What a shell command does, by the kind the engine logs as `/shell <op>`. */
const SHELL: Readonly<Record<string, Phrase>> = {
  tests: {
    ...phrase("Running tests", "Ran tests", "Run tests"),
    failed: "Tests failed",
  },
  build: {
    ...phrase("Building the project", "Built the project", "Build the project"),
    failed: "Build failed",
  },
  lint: {
    ...phrase("Running lint checks", "Ran lint checks", "Run lint checks"),
    failed: "Lint checks failed",
  },
  status: {
    ...phrase("Checking Git status", "Checked Git status", "Check Git status"),
    failed: "Git status check failed",
  },
  diff: {
    ...phrase("Reviewing changes", "Reviewed changes", "Review changes"),
    failed: "Review of changes failed",
  },
  search: {
    ...phrase("Searching files", "Searched files", "Search files"),
    failed: "File search failed",
  },
  list: {
    ...phrase("Listing files", "Listed files", "List files"),
    failed: "File listing failed",
  },
  command: COMMAND,
};

/** Node actions by verb; for computer and browser, any unknown operation. */
const NODE: Readonly<Record<ActionVerb, Phrase>> = {
  run: COMMAND,
  read: phrase("Reading file", "Read file", "Read file"),
  write: phrase("Writing file", "Wrote file", "Write file"),
  computer: phrase("Using computer", "Used computer", "Use computer"),
  browser: phrase("Using browser", "Used browser", "Use browser"),
};

const CHECK_SCREEN = phrase(
  "Checking the screen",
  "Checked the screen",
  "Check the screen",
);

/** What `/computer` can do, by the `type` of its request. */
const COMPUTER: Readonly<Record<string, Phrase>> = {
  screenshot: CHECK_SCREEN,
  get_desktop_state: CHECK_SCREEN,
  list_windows: phrase(
    "Checking open windows",
    "Checked open windows",
    "Check open windows",
  ),
  get_window_state: phrase(
    "Checking a window",
    "Checked a window",
    "Check a window",
  ),
  zoom: phrase(
    "Zooming in on a window",
    "Zoomed in on a window",
    "Zoom in on a window",
  ),
  click: phrase(
    "Clicking on the screen",
    "Clicked on the screen",
    "Click on the screen",
  ),
  move: phrase("Moving the pointer", "Moved the pointer", "Move the pointer"),
  scroll: phrase(
    "Scrolling on the screen",
    "Scrolled on the screen",
    "Scroll on the screen",
  ),
  type: phrase("Typing text", "Typed text", "Type text"),
  key: phrase("Pressing a key", "Pressed a key", "Press a key"),
  hotkey: phrase(
    "Pressing a keyboard shortcut",
    "Pressed a keyboard shortcut",
    "Press a keyboard shortcut",
  ),
};

/** What `/browser` can do for the AI, by the name the engine logs. */
const BROWSER: Readonly<Record<string, Phrase>> = {
  open: phrase("Opening a web page", "Opened a web page", "Open a web page"),
  snapshot: phrase(
    "Checking the web page",
    "Checked the web page",
    "Check the web page",
  ),
  screenshot: phrase(
    "Looking at the web page",
    "Looked at the web page",
    "Look at the web page",
  ),
  read: phrase(
    "Reading the web page",
    "Read the web page",
    "Read the web page",
  ),
  click: phrase(
    "Clicking on the web page",
    "Clicked on the web page",
    "Click on the web page",
  ),
  click_at: phrase(
    "Clicking on the web page",
    "Clicked on the web page",
    "Click on the web page",
  ),
  hover: phrase(
    "Pointing at the web page",
    "Pointed at the web page",
    "Point at the web page",
  ),
  check: phrase(
    "Ticking a box on the web page",
    "Ticked a box on the web page",
    "Tick a box on the web page",
  ),
  uncheck: phrase(
    "Unticking a box on the web page",
    "Unticked a box on the web page",
    "Untick a box on the web page",
  ),
  select: phrase(
    "Choosing an option on the web page",
    "Chose an option on the web page",
    "Choose an option on the web page",
  ),
  type: phrase(
    "Typing on the web page",
    "Typed on the web page",
    "Type on the web page",
  ),
  wait: phrase(
    "Waiting for the web page",
    "Waited for the web page",
    "Wait for the web page",
  ),
  steps: phrase(
    "Working on the web page",
    "Worked on the web page",
    "Work on the web page",
  ),
  script: phrase(
    "Running a browser script",
    "Ran a browser script",
    "Run a browser script",
  ),
  fill: phrase(
    "Filling in a field on the web page",
    "Filled in a field on the web page",
    "Fill in a field on the web page",
  ),
  press: phrase(
    "Pressing a key in the browser",
    "Pressed a key in the browser",
    "Press a key in the browser",
  ),
  scroll: phrase(
    "Scrolling the web page",
    "Scrolled the web page",
    "Scroll the web page",
  ),
  tabs: phrase(
    "Checking browser tabs",
    "Checked browser tabs",
    "Check browser tabs",
  ),
  tab: phrase(
    "Switching browser tabs",
    "Switched browser tabs",
    "Switch browser tabs",
  ),
  new_tab: phrase(
    "Opening a browser tab",
    "Opened a browser tab",
    "Open a browser tab",
  ),
  close_tab: phrase(
    "Closing a browser tab",
    "Closed a browser tab",
    "Close a browser tab",
  ),
  back: phrase(
    "Going back in the browser",
    "Went back in the browser",
    "Go back in the browser",
  ),
  forward: phrase(
    "Going forward in the browser",
    "Went forward in the browser",
    "Go forward in the browser",
  ),
  reload: phrase(
    "Reloading the web page",
    "Reloaded the web page",
    "Reload the web page",
  ),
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
function nodePhrase({ verb, target }: Action): Phrase {
  const generic = NODE[verb];
  if (verb !== "computer" && verb !== "browser") {
    return generic;
  }
  const [known, op] =
    verb === "computer" ? [COMPUTER, computerOp(target)] : [BROWSER, target];
  return Object.hasOwn(known, op) ? (known[op] ?? generic) : generic;
}

/** The operations on a platform's connections. */
function connectionOps(platform: string): Readonly<Record<string, Phrase>> {
  return {
    connections: phrase(
      `Listing ${platform} connections`,
      `Listed ${platform} connections`,
      `List ${platform} connections`,
    ),
    channels: phrase(
      `Listing ${platform} channels`,
      `Listed ${platform} channels`,
      `List ${platform} channels`,
    ),
    send: phrase(
      `Sending to ${platform}`,
      `Sent to ${platform}`,
      `Send to ${platform}`,
    ),
    reply: phrase(
      `Replying on ${platform}`,
      `Replied on ${platform}`,
      `Reply on ${platform}`,
    ),
    react: phrase(
      `Reacting on ${platform}`,
      `Reacted on ${platform}`,
      `React on ${platform}`,
    ),
    unreact: phrase(
      `Removing reaction on ${platform}`,
      `Removed reaction on ${platform}`,
      `Remove reaction on ${platform}`,
    ),
    recent: phrase(
      `Reading recent ${platform} messages`,
      `Read recent ${platform} messages`,
      `Read recent ${platform} messages`,
    ),
    // These ask the platform itself, also for what the engine never kept.
    history: phrase(
      `Reading older ${platform} messages`,
      `Read older ${platform} messages`,
      `Read older ${platform} messages`,
    ),
    thread: phrase(
      `Reading a ${platform} thread`,
      `Read a ${platform} thread`,
      `Read a ${platform} thread`,
    ),
    message: phrase(
      `Reading a ${platform} message`,
      `Read a ${platform} message`,
      `Read a ${platform} message`,
    ),
    around: phrase(
      `Reading nearby ${platform} messages`,
      `Read nearby ${platform} messages`,
      `Read nearby ${platform} messages`,
    ),
    search: phrase(
      `Searching ${platform} messages`,
      `Searched ${platform} messages`,
      `Search ${platform} messages`,
    ),
    upload: phrase(
      `Uploading files to ${platform}`,
      `Uploaded files to ${platform}`,
      `Upload files to ${platform}`,
    ),
    attachments: phrase(
      `Listing ${platform} attachments`,
      `Listed ${platform} attachments`,
      `List ${platform} attachments`,
    ),
    read_file: phrase(
      `Reading a file from ${platform}`,
      `Read a file from ${platform}`,
      `Read a file from ${platform}`,
    ),
    rich: phrase(
      `Sending a rich message to ${platform}`,
      `Sent a rich message to ${platform}`,
      `Send a rich message to ${platform}`,
    ),
    edit: phrase(
      `Editing a ${platform} message`,
      `Edited a ${platform} message`,
      `Edit a ${platform} message`,
    ),
    delete: phrase(
      `Deleting a ${platform} message`,
      `Deleted a ${platform} message`,
      `Delete a ${platform} message`,
    ),
    pin: phrase(
      `Pinning a ${platform} message`,
      `Pinned a ${platform} message`,
      `Pin a ${platform} message`,
    ),
    unpin: phrase(
      `Unpinning a ${platform} message`,
      `Unpinned a ${platform} message`,
      `Unpin a ${platform} message`,
    ),
    link: phrase(
      `Linking a ${platform} message`,
      `Linked a ${platform} message`,
      `Link a ${platform} message`,
    ),
    info: phrase(
      `Checking ${platform} channel details`,
      `Checked ${platform} channel details`,
      `Check ${platform} channel details`,
    ),
    api: phrase(
      `Calling the ${platform} bot API`,
      `Called the ${platform} bot API`,
      `Call the ${platform} bot API`,
    ),
  };
}

/**
 * The operations of the agent's structured tools, as the engine logs them:
 * only `/<family> <op>`, never the request.
 */
const AGENT: Readonly<Record<string, Readonly<Record<string, Phrase>>>> = {
  doc: {
    context: phrase("Recalling memory", "Recalled memory", "Recall memory"),
    read: phrase("Reading document", "Read document", "Read document"),
    search: phrase(
      "Searching documents",
      "Searched documents",
      "Search documents",
    ),
    create: phrase("Creating document", "Created document", "Create document"),
    edit: phrase("Editing document", "Edited document", "Edit document"),
    link: phrase("Linking document", "Linked document", "Link document"),
    history: phrase(
      "Reading document history",
      "Read document history",
      "Read document history",
    ),
  },
  // A `read`, `edit`, or `link` of the bot's own memory documents or the
  // shared profile of the user: the engine logs it under this name.
  memory: {
    read: phrase("Reading memory", "Read memory", "Read memory"),
    edit: phrase("Updating memory", "Updated memory", "Update memory"),
    link: phrase("Linking to memory", "Linked to memory", "Link to memory"),
  },
  chat: {
    title: phrase("Naming chat", "Named chat", "Name chat"),
  },
  room: {
    call: phrase("Bringing in others", "Brought in others", "Bring in others"),
  },
  files: {
    list: phrase("Looking up files", "Looked up files", "Look up files"),
    read: phrase("Reading a file", "Read a file", "Read a file"),
  },
  history: {
    search: phrase(
      "Searching chat history",
      "Searched chat history",
      "Search chat history",
    ),
    read: phrase(
      "Reading chat history",
      "Read chat history",
      "Read chat history",
    ),
  },
  task: {
    create: phrase("Creating task", "Created task", "Create task"),
    list: phrase("Listing tasks", "Listed tasks", "List tasks"),
    read: phrase("Reading task", "Read task", "Read task"),
    update: phrase("Updating task", "Updated task", "Update task"),
    complete: phrase("Completing task", "Completed task", "Complete task"),
  },
  schedule: {
    now: phrase("Checking time", "Checked time", "Check time"),
    create: phrase("Creating schedule", "Created schedule", "Create schedule"),
    list: phrase("Listing schedules", "Listed schedules", "List schedules"),
    cancel: phrase(
      "Cancelling schedule",
      "Cancelled schedule",
      "Cancel schedule",
    ),
    upgrade: phrase(
      "Upgrading reminder",
      "Upgraded reminder",
      "Upgrade reminder",
    ),
  },
  skill: {
    create: phrase("Creating skill", "Created skill", "Create skill"),
    list: phrase("Listing skills", "Listed skills", "List skills"),
    read: phrase("Reading skill", "Read skill", "Read skill"),
    update: phrase("Updating skill", "Updated skill", "Update skill"),
    enable: phrase("Enabling skill", "Enabled skill", "Enable skill"),
    disable: phrase("Disabling skill", "Disabled skill", "Disable skill"),
    promote: phrase(
      "Sharing skill with all bots",
      "Shared skill with all bots",
      "Share skill with all bots",
    ),
    demote: phrase(
      "Limiting skill to one bot",
      "Limited skill to one bot",
      "Limit skill to one bot",
    ),
  },
  mcp: {
    list: phrase(
      "Listing MCP servers",
      "Listed MCP servers",
      "List MCP servers",
    ),
    tools: phrase("Listing MCP tools", "Listed MCP tools", "List MCP tools"),
    call: {
      ...phrase("Calling MCP tool", "Called MCP tool", "Call MCP tool"),
      failed: "MCP tool failed",
    },
    query: phrase("Reading MCP result", "Read MCP result", "Read MCP result"),
  },
  // The others read as `managed` says.
  manage: {
    mcp: phrase(
      "Checking MCP servers",
      "Checked MCP servers",
      "Check MCP servers",
    ),
    mcp_oauth: phrase(
      "Checking MCP sign-ins",
      "Checked MCP sign-ins",
      "Check MCP sign-ins",
    ),
    change_mcp: phrase(
      "Changing MCP servers",
      "Changed MCP servers",
      "Change MCP servers",
    ),
  },
  discord: connectionOps("Discord"),
  slack: connectionOps("Slack"),
  web: {
    search: phrase("Searching the web", "Searched the web", "Search the web"),
    read: phrase("Reading a web page", "Read a web page", "Read a web page"),
  },
  webhook: {
    connections: phrase("Listing webhooks", "Listed webhooks", "List webhooks"),
    send: phrase("Posting to webhook", "Posted to webhook", "Post to webhook"),
  },
  nodes: {
    list: phrase("Listing nodes", "Listed nodes", "List nodes"),
    capabilities: phrase(
      "Checking node capabilities",
      "Checked node capabilities",
      "Check node capabilities",
    ),
  },
  // Commands that run on while the reply goes on; each ends in a `job_done`.
  job: {
    start: phrase(
      "Starting a background command",
      "Started a background command",
      "Start a background command",
    ),
    list: phrase(
      "Listing background commands",
      "Listed background commands",
      "List background commands",
    ),
    read: phrase(
      "Checking a background command",
      "Checked a background command",
      "Check a background command",
    ),
    stop: phrase(
      "Stopping a background command",
      "Stopped a background command",
      "Stop a background command",
    ),
  },
  bots: {
    list: phrase("Listing bots", "Listed bots", "List bots"),
    send: phrase("Messaging bot", "Messaged bot", "Message bot"),
    delegate: phrase(
      "Delegating to bot",
      "Delegated to bot",
      "Delegate to bot",
    ),
    status: phrase(
      "Checking bot status",
      "Checked bot status",
      "Check bot status",
    ),
    cancel: phrase(
      "Cancelling bot work",
      "Cancelled bot work",
      "Cancel bot work",
    ),
  },
  notify: {
    list: phrase(
      "Listing chats to notify",
      "Listed chats to notify",
      "List chats to notify",
    ),
    send: phrase("Notifying a chat", "Notified a chat", "Notify a chat"),
  },
};

const UNKNOWN = phrase("Running action", "Ran action", "Run action");

/** A step of `/images`. */
function pictured(op: string): Phrase | undefined {
  switch (op) {
    case "send":
      return {
        doing: t("chat.picture.send.doing"),
        done: t("chat.picture.send.done"),
        base: t("chat.picture.send"),
        refused: t("chat.picture.send.failed"),
      };
    case "generate":
      return {
        doing: t("chat.picture.make.doing"),
        done: t("chat.picture.make.done"),
        base: t("chat.picture.make"),
        refused: t("chat.picture.failed"),
      };
    default:
      return undefined;
  }
}

/** A `/manage` request that ran without an approval. */
function managed(op: string): Phrase | undefined {
  if (!isManageOp(op)) {
    return undefined;
  }
  // The one read whose label is not in English everywhere.
  return op === "image_accounts" ||
    manageText(op, null).label.startsWith("Read ")
    ? phrase(
        "Checking Croffle settings",
        "Checked Croffle settings",
        "Check Croffle settings",
      )
    : phrase(
        "Changing Croffle settings",
        "Changed Croffle settings",
        "Change Croffle settings",
      );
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
function shellPhrase(text: string): Phrase {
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
    shell: null,
    agent: false,
    silent: false,
    untrusted: false,
  };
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
    const room = `${platformNames[channel.platform]} room`;
    const recent = channel.verb === "recent";
    return {
      ...plain,
      silent: recent,
      untrusted: recent,
      phrase:
        channel.verb === "say"
          ? phrase(`Sending to ${room}`, `Sent to ${room}`, `Send to ${room}`)
          : channel.verb === "react"
            ? phrase(
                `Reacting in ${room}`,
                `Reacted in ${room}`,
                `React in ${room}`,
              )
            : phrase(`Reading ${room}`, `Read ${room}`, `Read ${room}`),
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
        : family === "images"
          ? pictured(op)
          : undefined;
  const agent = named !== undefined;
  return {
    ...plain,
    agent,
    silent: agent && (family === "doc" || family === "memory"),
    phrase: named ?? UNKNOWN,
  };
}

/** What a memory step is about, by the `scope` the engine logs. */
const SCOPES: Readonly<Record<string, string>> = {
  soul: "Personality",
  user: "Your profile",
  memory: "Long-term memory",
  thread: "This chat's notes",
  // All a bot starts from, which `/doc context` reads at once.
  context: "Bot context",
};

/** A memory scope in words, or undefined for one the app does not know. */
export function scopeName(scope: string): string | undefined {
  return Object.hasOwn(SCOPES, scope) ? SCOPES[scope] : undefined;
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
    change,
    purpose ?? programsOf(detail),
    query ?? sources?.join(", "),
    service,
    tool,
    scope === undefined ? undefined : scopeName(scope),
    host,
    page === undefined ? undefined : `page ${String(page)}`,
    continued === true ? "continued" : undefined,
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
      return "Rejected as invalid.";
    case "forbidden":
      return "Not allowed.";
    case "conflict":
      return "The reply ended, or something changed first.";
    case "limited":
      return "Over a limit, or the answer was too large.";
    case "unavailable":
      return "Unavailable. Try again shortly.";
    case "unauthorized":
      return "This device is no longer authorized.";
    default:
      return `Failed (${code}).`;
  }
}

/** "Couldn't check time". */
export function failed(phrase: Phrase): string {
  return (
    phrase.refused ??
    `Couldn't ${phrase.base.charAt(0).toLowerCase()}${phrase.base.slice(1)}`
  );
}
