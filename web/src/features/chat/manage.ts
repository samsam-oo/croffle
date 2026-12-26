/**
 * The AI's requests to read or change croffle itself (`/manage`), as the app
 * words them. The log holds only the fixed name of a request; what exactly it
 * asks comes from `POST /api/manage` (manageFlow.ts) to a device that reviews
 * it, and goes nowhere else.
 */
import type { Json } from "../connection/http";

/** One kind of request, by the fixed name the engine logs. */
interface Operation {
  /** What it does, as a plain request. */
  readonly label: string;
  /** What it covers and what follows from it. */
  readonly scope: string;
  /** It only reads: the answer goes to the bot. */
  readonly reads?: true;
  /** More exact labels, by the `op` or `action` of its body. */
  readonly kinds?: Readonly<Record<string, string>>;
}

const OPERATIONS = {
  bots: {
    label: "Read the bot list",
    scope: "The name and chat of every bot.",
    reads: true,
  },
  nodes: {
    label: "Read the nodes",
    scope: "Every paired computer, whether it is online, and what it may do.",
    reads: true,
  },
  devices: {
    label: "Read the devices",
    scope:
      "Every paired device with its browser and last connection. No IP addresses.",
    reads: true,
  },
  chats: {
    label: "Read the chat list",
    scope: "The titles of every bot's chats and folders. No messages.",
    reads: true,
  },
  ai: {
    label: "Read the AI accounts",
    scope: "Every AI account with who is signed in, and each bot's models.",
    reads: true,
  },
  helper: {
    label: "Read the helper model",
    scope: "The account and model for croffle's own small tasks.",
    reads: true,
  },
  approvals: {
    label: "Read the approval settings",
    scope: "What each bot may do without asking.",
    reads: true,
  },
  learning: {
    label: "Read the learning settings",
    scope:
      "What each bot learns by itself from its chats and Discord conversations.",
    reads: true,
  },
  telemetry: {
    label: "Read the telemetry setting",
    scope: "Whether this engine sends usage reports.",
    reads: true,
  },
  mcp: {
    label: "Read the MCP servers",
    scope:
      "Every server's address or command, and which bots may use it. No sign-ins.",
    reads: true,
  },
  mcp_oauth: {
    label: "Read the MCP sign-ins",
    scope: "Which MCP servers are signed in. No tokens.",
    reads: true,
  },
  mcp_node: {
    label: "Read a node's MCP servers",
    scope: "The names of the MCP servers set up on one node.",
    reads: true,
  },
  integrations: {
    label: "Read the integrations",
    scope:
      "Every connected app account with who is signed in, and which bots may use it. No keys.",
    reads: true,
  },
  channels: {
    label: "Read the channels",
    scope:
      "Every Discord, Slack, and webhook connection with its rules and directions. No tokens.",
    reads: true,
  },
  history: {
    label: "Read a chat's history",
    scope: "The messages of one chat, which may be another bot's.",
    reads: true,
  },
  models: {
    label: "Read an account's models",
    scope: "The models one AI account offers.",
    reads: true,
  },
  create_bot: {
    label: "Create a bot",
    scope: "Adds a bot with its own chat for every paired device.",
  },
  pair_node: {
    label: "Pair a new node",
    scope:
      "Makes a one-time link, shown only here, that lets a computer join this engine.",
  },
  node_scopes: {
    label: "Change what a node allows",
    scope:
      "Sets what bots may do on that computer, such as running commands or controlling its screen. The bots that may use it change only if “Bots” is listed below.",
  },
  node_name: {
    label: "Rename a node",
    scope: "Changes only the name shown for that computer.",
  },
  revoke_device: {
    label: "Revoke a device or node",
    scope:
      "It loses access at once and has to be paired again. Schedules it approved are deleted.",
  },
  chat: {
    label: "Change the chat list",
    scope: "The chat list is shared by every paired device.",
    kinds: {
      chat: "Create a chat",
      folder: "Create a folder",
      rename: "Rename a chat or folder",
      reorder: "Reorder the chat list",
      move: "Move a chat",
      pin: "Pin or unpin a chat",
      archive: "Archive or restore a chat or folder",
      organize: "Sort chats into folders",
      undo_organize: "Undo sorting chats into folders",
    },
  },
  cancel_turn: {
    label: "Stop a reply",
    scope: "Ends a bot's running reply. What it already did stays done.",
  },
  schedules: {
    label: "Manage schedules",
    scope: "The reminders and scheduled prompts of one chat.",
    kinds: { list: "Read schedules", cancel: "Cancel a schedule" },
  },
  add_account: {
    label: "Add an AI account",
    scope: "Adds an account without a sign-in.",
  },
  rename_account: {
    label: "Rename an AI account",
    scope: "Changes only the name shown for that account.",
  },
  remove_account: {
    label: "Remove an AI account",
    scope:
      "Deletes its sign-in from the engine. Bots that use it need another account.",
  },
  login: {
    label: "Sign in to an AI account",
    scope: "You sign in yourself. The bot never sees the link or the code.",
    kinds: {
      start: "Start signing in to an AI account",
      poll: "Check an AI account's sign-in",
      check: "Check an AI account",
      cancel: "Cancel an AI account's sign-in",
      submit: "Finish signing in to an AI account",
    },
  },
  set_ai: {
    label: "Change a bot's models",
    scope: "Sets which accounts and models the bot answers with.",
  },
  set_helper: {
    label: "Change the helper model",
    scope: "Sets the account and model for croffle's own small tasks.",
  },
  set_approvals: {
    label: "Change approval settings",
    scope:
      "Sets what a bot may do without asking. With auto, actions of that kind run without your approval.",
  },
  set_learning: {
    label: "Change what a bot learns",
    scope:
      "Sets what a bot learns by itself from its chats and Discord conversations. Learning uses extra model calls.",
  },
  set_telemetry: {
    label: "Change the telemetry setting",
    scope: "Sets whether this engine sends usage reports.",
  },
  change_mcp: {
    label: "Change the MCP servers",
    scope:
      "The bots you allow can use every tool of the server. A command runs on the chosen node.",
    kinds: {
      add: "Add an MCP server",
      assign: "Change which bots use an MCP server",
      remove: "Remove an MCP server",
    },
  },
  change_mcp_oauth: {
    label: "Change an MCP sign-in",
    scope: "You sign in yourself. The bot never sees the link.",
    kinds: {
      start: "Start signing in to an MCP server",
      cancel: "Cancel an MCP server's sign-in",
      disconnect: "Sign out of an MCP server",
    },
  },
  change_integrations: {
    label: "Change the integrations",
    scope:
      "The bots you allow can use the app as you. They never see keys or links.",
    kinds: {
      add_profile: "Add a Composio provider",
      replace_key: "Replace a Composio API key",
      remove_profile: "Remove a Composio provider and its app accounts",
      apps: "Read the apps Composio offers",
      existing: "Read a Composio provider's sign-ins",
      import: "Add an existing app account",
      start: "Start connecting an app account",
      poll: "Check an app account's sign-in",
      finish: "Finish connecting an app account",
      cancel: "Cancel an app account's sign-in",
      assign: "Change which bots use an app account",
      rename: "Rename an app account",
      confirm: "Let a bot use an app account without asking",
      disconnect: "Disconnect an app account",
    },
  },
  change_channels: {
    label: "Change the channels",
    scope:
      "Sets where a bot reads and answers messages, and who can reach it there.",
    kinds: {
      save: "Save a channel connection",
      patch: "Change a channel connection",
      remove: "Remove a channel connection",
      test: "Test a channel's rules",
    },
  },
  connected_apps: {
    label: "Manage connected apps",
    scope:
      "Apps connected to a bot can reach what they are allowed, up to chatting with it. Connecting a new app stays with you.",
    kinds: {
      get: "Read a bot's connected apps and their messages",
      permissions: "Change what a connected app may do",
      disconnect: "Disconnect an app from a bot",
      dismiss: "Dismiss a connected app's message",
      reply: "Reply to a connected app",
      send: "Send a message to a connected app",
    },
  },
  local: {
    label: "Change this app",
    scope: "Applies only on the device that approves it, in this open page.",
    kinds: {
      theme: "Change the theme here",
      compact_chats: "Change the chat list's density here",
      pane_width: "Resize the chat list here",
      folder: "Open or close a folder here",
      search_chats: "Filter the chat list here",
      chat_model: "Pick a chat's model here",
      open_chats: "Show the chat list here",
      open_chat: "Open a chat here",
      open_screen: "Open a node's screen here",
      open_browser: "Open a bot's browser here",
      new_chat: "Open a new chat draft here",
      screen_view: "Resize or move the floating screen here",
      close_screen: "Close the floating screen here",
      reconnect_screen: "Reconnect the floating screen here",
      offer_takeover: "Point to the button that takes control here",
      return_control: "Give control of the screen back here",
      draft: "Put a draft in a message field here, without sending it",
      open_disconnect: "Ask whether to disconnect this device",
      open_settings: "Open Settings here",
      close_settings: "Close Settings here",
    },
  },
} as const satisfies Readonly<Record<string, Operation>>;

export type ManageOp = keyof typeof OPERATIONS;

/** Requests that can change something but only read with this kind. */
const READING: Readonly<Record<string, true>> = {
  "schedules list": true,
  "login poll": true,
  "login check": true,
  "change_integrations apps": true,
  "change_integrations existing": true,
  "change_integrations poll": true,
  "change_channels test": true,
  "connected_apps get": true,
};

export function isManageOp(value: string): value is ManageOp {
  return Object.hasOwn(OPERATIONS, value);
}

/** The request an approval's text names, or null when it is something else. */
export function manageOp(action: string): ManageOp | null {
  const [, name = ""] = /^\/manage ([a-z_]+)$/u.exec(action) ?? [];
  return isManageOp(name) ? name : null;
}

/** A reviewed request, exactly as the engine will run it. */
export interface ManageRequest {
  readonly op: ManageOp;
  readonly id?: number;
  readonly body?: Readonly<Record<string, Json>>;
  readonly credentials?: boolean;
}

/** `op` of the body, or `action` of a sign-in; "" without one. */
export function bodyKind({ op, body }: ManageRequest): string {
  const kind = body?.[op === "login" ? "action" : "op"];
  return typeof kind === "string" ? kind : "";
}

export interface ManageText {
  readonly label: string;
  readonly scope: string;
  readonly reads: boolean;
}

/** What a request does, more exactly once it was reviewed. */
export function manageText(
  op: ManageOp,
  request: ManageRequest | null,
): ManageText {
  const { label, scope, reads, kinds }: Operation = OPERATIONS[op];
  const kind = request === null ? "" : bodyKind(request);
  return {
    label:
      kinds !== undefined && Object.hasOwn(kinds, kind)
        ? (kinds[kind] ?? label)
        : label,
    scope,
    reads: reads === true || Object.hasOwn(READING, `${op} ${kind}`),
  };
}

/** `value` as indented JSON with exact numbers, only to be read. */
export function prettyJson(value: Json, indent = ""): string {
  if (typeof value === "bigint") {
    return value.toString();
  }
  if (typeof value !== "object" || value === null) {
    return JSON.stringify(value);
  }
  const inner = `${indent}  `;
  const lines = Array.isArray(value)
    ? value.map((item) => `${inner}${prettyJson(item, inner)}`)
    : Object.entries(value).map(
        ([key, item]) =>
          `${inner}${JSON.stringify(key)}: ${prettyJson(item, inner)}`,
      );
  const inside = lines.length === 0 ? "" : `\n${lines.join(",\n")}\n${indent}`;
  return Array.isArray(value) ? `[${inside}]` : `{${inside}}`;
}

/** Why a request did not run, from the engine's fault code. */
export function manageFault(code: string): string {
  switch (code) {
    case "invalid":
      return "The engine refused this request as invalid.";
    case "forbidden":
      return "Not allowed, or the provider refused it.";
    case "conflict":
      return "It was already decided, or something changed first.";
    case "not_found":
      return "What it is about no longer exists.";
    case "limited":
      return "Over a limit, or too many requests. Try again later.";
    case "unauthorized":
      return "This device is no longer authorized.";
    case "unavailable":
      return "The engine or the provider could not finish it.";
    default:
      return `Failed (${code}).`;
  }
}
